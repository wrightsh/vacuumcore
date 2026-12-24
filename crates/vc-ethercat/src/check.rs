//! The bus as found, compared with the bus file (decision D19), and a
//! starter bus file for `vc-bench --scan`.

use std::fmt::Write as _;

use vc_config::{Catalogue, ParamDef, ParamType, ResolvedBus};

use crate::Error;

/// What a slave reports about itself in its SII.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlaveIdentity {
    /// Ring position, counting from 0 at the master.
    pub position: u16,
    pub vendor_id: u32,
    pub product_code: u32,
}

impl SlaveIdentity {
    /// The catalogue name of this terminal, or its identity in hex.
    fn describe(&self, catalogue: &Catalogue) -> String {
        match catalogue.find(self.vendor_id, self.product_code) {
            Some(t) => t.name.clone(),
            None => format!(
                "unknown {:#010x}:{:#010x}",
                self.vendor_id, self.product_code
            ),
        }
    }
}

/// Compare the slaves on the bus with the bus file, position by position.
/// Any missing, extra, or wrong-type slave is an error carrying a table of
/// every position, so the whole picture is in one message.
pub fn check_bus(
    bus: &ResolvedBus,
    found: &[SlaveIdentity],
    catalogue: &Catalogue,
) -> Result<(), Error> {
    let rows = bus.slaves.len().max(found.len());
    let mut table = Vec::with_capacity(rows);
    let mut differences = 0;
    for position in 0..rows {
        let expected = bus.slaves.get(position);
        let actual = found.get(position);
        let status = match (expected, actual) {
            (Some(e), Some(a))
                if e.terminal.vendor_id == a.vendor_id
                    && e.terminal.product_code == a.product_code =>
            {
                "ok"
            }
            (Some(_), Some(_)) => "wrong type",
            (Some(_), None) => "missing",
            (None, _) => "not in the file",
        };
        if status != "ok" {
            differences += 1;
        }
        table.push([
            position.to_string(),
            expected.map_or("-".into(), |s| format!("{} {}", s.name, s.terminal.name)),
            actual.map_or("-".into(), |s| s.describe(catalogue)),
            status.to_owned(),
        ]);
    }
    if differences == 0 {
        return Ok(());
    }
    Err(Error::BusMismatch {
        differences,
        table: format_table(["pos", "bus file", "on the bus", ""], &table),
    })
}

/// Compare the settings stored in each serial port's terminal with the bus
/// file and with what the protocol needs (decision D179). `read` gets an object from the slave at a position.
/// Nothing is written.
pub fn check_ports(
    bus: &ResolvedBus,
    mut read: impl FnMut(u16, &ParamDef) -> Result<u32, Error>,
) -> Result<(), Error> {
    for port in &bus.ports {
        let slave = &bus.slaves[port.slave];
        let (mut problems, mut commands) = (Vec::new(), Vec::new());
        for setting in port.stored() {
            let def = &setting.def;
            let Some(problem) = setting.problem(read(slave.position, def)?) else {
                continue;
            };
            problems.push(problem);
            let ty = match def.ty {
                ParamType::U8 => "uint8",
                ParamType::U16 => "uint16",
                ParamType::U32 => "uint32",
            };
            commands.push(format!(
                "  ethercat download -p {} {:#06x} {} {} --type {ty}",
                slave.position, def.index, def.subindex, setting.value
            ));
        }
        if !problems.is_empty() {
            return Err(Error::PortSettings {
                port: slave.name.clone(),
                position: slave.position,
                problems: problems.join("; "),
                commands: commands.join("\n"),
            });
        }
    }
    Ok(())
}

fn format_table(header: [&str; 4], rows: &[[String; 4]]) -> String {
    let mut widths = header.map(str::len);
    for row in rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    let mut line = |cells: [&str; 4]| {
        let _ = writeln!(
            out,
            "  {:>w0$}  {:<w1$}  {:<w2$}  {}",
            cells[0],
            cells[1],
            cells[2],
            cells[3],
            w0 = widths[0],
            w1 = widths[1],
            w2 = widths[2],
        );
    };
    line(header);
    for row in rows {
        line([&row[0], &row[1], &row[2], &row[3]]);
    }
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A bus file for the slaves found, to edit and pass to `--config`.
/// Terminals missing from the catalogue are written as comments.
pub fn starter_file(found: &[SlaveIdentity], catalogue: &Catalogue) -> String {
    let mut out = String::from(
        "# Written by `vc-bench --scan` from the bus as found. Rename the\n\
         # slaves, set parameters, and add [[sim.link]] entries as needed.\n\
         \n\
         cycle_ms = 10\n",
    );
    for slave in found {
        let position = slave.position;
        match catalogue.find(slave.vendor_id, slave.product_code) {
            Some(t) => {
                let name = format!("{}_{position}", t.name.to_lowercase());
                let _ = write!(
                    out,
                    "\n[[slave]]\nposition = {position}\ntype = \"{}\"\nname = \"{name}\"\n",
                    t.name
                );
            }
            None => {
                let _ = write!(
                    out,
                    "\n# Position {position}: vendor {:#010x}, product {:#010x} is not in the\n\
                     # catalogue. Add a catalogue file for it (--catalog), then a [[slave]] here.\n",
                    slave.vendor_id, slave.product_code
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use vc_config::{BENCH_CONFIG, resolve};

    use super::*;

    fn catalogue() -> Catalogue {
        Catalogue::builtin().unwrap()
    }

    fn bench() -> ResolvedBus {
        resolve("bench.toml", BENCH_CONFIG, &catalogue()).unwrap()
    }

    /// The identities the bench file expects.
    fn as_found(bus: &ResolvedBus) -> Vec<SlaveIdentity> {
        bus.slaves
            .iter()
            .map(|s| SlaveIdentity {
                position: s.position,
                vendor_id: s.terminal.vendor_id,
                product_code: s.terminal.product_code,
            })
            .collect()
    }

    #[test]
    fn the_bench_matches_its_file() {
        let bus = bench();
        check_bus(&bus, &as_found(&bus), &catalogue()).unwrap();
    }

    #[test]
    fn differences_are_reported_as_one_table() {
        let bus = bench();
        let mut found = as_found(&bus);
        // Positions 3 and 4 swapped, the relay missing, and two extras: a
        // known type and an unknown one.
        found.swap(3, 4);
        for (n, s) in found.iter_mut().enumerate() {
            s.position = u16::try_from(n).unwrap();
        }
        let el1008 = found[2];
        found.truncate(6);
        found.push(SlaveIdentity {
            position: 6,
            ..el1008
        });
        found.push(SlaveIdentity {
            position: 7,
            vendor_id: 0x99,
            product_code: 0x1234,
        });
        let err = check_bus(&bus, &found, &catalogue()).unwrap_err();
        let expected = "\
the bus does not match the bus file (4 differences):
  pos  bus file        on the bus
    0  coupler EK1100  EK1100                         ok
    1  do EL2008       EL2008                         ok
    2  di EL1008       EL1008                         ok
    3  ai EL3062       EL4002                         wrong type
    4  ao EL4002       EL3062                         wrong type
    5  tc EL3314       EL3314                         ok
    6  relay EL2624    EL1008                         wrong type
    7  -               unknown 0x00000099:0x00001234  not in the file";
        let expected: Vec<&str> = expected.lines().map(str::trim_end).collect();
        assert_eq!(err.to_string().lines().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn missing_slaves_and_an_empty_bus() {
        let bus = bench();
        let found = as_found(&bus);
        let err = check_bus(&bus, &found[..5], &catalogue()).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("(2 differences)"), "{text}");
        assert!(
            text.contains("    5  tc EL3314       -           missing"),
            "{text}"
        );
        let err = check_bus(&bus, &[], &catalogue()).unwrap_err();
        assert!(err.to_string().contains("(7 differences)"));
    }

    #[test]
    fn the_starter_file_resolves_to_the_same_bus() {
        let bus = bench();
        let text = starter_file(&as_found(&bus), &catalogue());
        let scanned = resolve("scan.toml", &text, &catalogue()).unwrap();
        let types = |b: &ResolvedBus| -> Vec<String> {
            b.slaves.iter().map(|s| s.terminal.name.clone()).collect()
        };
        assert_eq!(types(&scanned), types(&bus));
        assert_eq!(scanned.slaves[3].name, "el3062_3");
        check_bus(&scanned, &as_found(&bus), &catalogue()).unwrap();
    }

    /// The EL6021 is written as a terminal; that it is a port is for the
    /// person editing the file (Goal 17).
    #[test]
    fn the_starter_file_knows_the_el6021() {
        let found = [SlaveIdentity {
            position: 0,
            vendor_id: 2,
            product_code: 0x1785_3052,
        }];
        let text = starter_file(&found, &catalogue());
        let bus = resolve("scan.toml", &text, &catalogue()).unwrap();
        assert_eq!(bus.slaves[0].name, "el6021_0");
        assert_eq!(bus.signals.len(), 46);
        assert!(bus.slaves[0].sdos.is_empty());
        check_bus(&bus, &found, &catalogue()).unwrap();
    }

    /// D179: a stored setting that differs stops the start, naming both
    /// values; nothing else is read.
    #[test]
    fn a_ports_stored_settings_are_checked() {
        let text = r#"
            [[slave]]
            position = 0
            type = "EK1100"
            [[slave]]
            position = 1
            type = "EL6021"
            name = "com"
            [slave.port]
            protocol = "modbus-rtu"
            baud = 9600
            frame = "8E1"
        "#;
        let bus = resolve("bus.toml", text, &catalogue()).unwrap();
        let mut asked = Vec::new();
        check_ports(&bus, |position, def| {
            asked.push((position, def.index, def.subindex));
            Ok(match def.index {
                0x4073 => 6,
                0x4074 => 4,
                _ => 1,
            })
        })
        .unwrap();
        assert_eq!(asked, [(1, 0x4073, 0), (1, 0x4074, 0), (1, 0x4075, 1)]);

        // As Beckhoff gives the defaults: 9600, 8N1, full duplex.
        let as_shipped = |_, def: &ParamDef| {
            Ok(match def.index {
                0x4073 => 6,
                0x4074 => 3,
                _ => 0,
            })
        };
        let err = check_ports(&bus, as_shipped).unwrap_err().to_string();
        for part in [
            "`com` (position 1)",
            "stored frame is 8N1",
            "bus file asks for 8E1",
            "ethercat download -p 1 0x4074 0 4 --type uint16",
            "stored duplex is full, and Modbus RTU needs half",
            "ethercat download -p 1 0x4075 1 1 --type uint8",
        ] {
            assert!(err.contains(part), "{part}: {err}");
        }
        assert!(!err.contains("0x4073"), "{err}");

        // A terminal that cannot be read stops the start too.
        let broken = |_, _: &ParamDef| Err(Error::LinkDown);
        assert!(matches!(check_ports(&bus, broken), Err(Error::LinkDown)));
        check_ports(&bench(), broken).unwrap();
    }

    #[test]
    fn unknown_terminals_are_left_as_comments() {
        let found = [SlaveIdentity {
            position: 0,
            vendor_id: 0x99,
            product_code: 0x1234,
        }];
        let text = starter_file(&found, &catalogue());
        assert!(text.contains("# Position 0: vendor 0x00000099, product 0x00001234"));
        assert!(!text.contains("\n[[slave]]"));
    }
}
