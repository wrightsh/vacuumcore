//! What serial ports add to a cycle (Goal 17 step 17.7): the time of the two
//! port steps of the cyclic task, against the simulator, one cycle every
//! 10 ms so that the caches are as cold as in the task. The simulator's own
//! time is not in it. Run it in release:
//!
//! ```text
//! cargo run --release -p vc-sim --example port_cost -- [ports] [instruments on each] [paced]
//! ```

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use vc_config::{Catalogue, resolve};
use vc_io::{IoBackend, Ports};
use vc_sim::SimBackend;

const CYCLES: usize = 1500;
const CYCLE: Duration = Duration::from_millis(10);

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mut number = |default: usize| args.next().map_or(Ok(default), |a| a.parse());
    let (ports, each) = (number(1)?, number(1)?);
    // A third argument of 0 runs the cycles one after another.
    let paced = number(1)? != 0;
    let mut text = "[[slave]]\nposition = 0\ntype = \"EK1100\"\n".to_owned();
    for p in 1..=ports {
        write!(
            text,
            "[[slave]]\nposition = {p}\ntype = \"EL6021\"\nname = \"com{p}\"\n\
             port = {{ protocol = \"modbus-rtu\", baud = 9600, frame = \"8E1\" }}\n"
        )?;
        for i in 1..=each {
            write!(
                text,
                "[[instrument]]\nname = \"tc{p}_{i}\"\nport = \"com{p}\"\naddress = {i}\n\
                 type = \"E5CC\"\nparam = {{ decimals = 1 }}\n"
            )?;
        }
    }
    let bus = resolve("cost.toml", &text, &Catalogue::builtin()?)?;
    let mut sim = SimBackend::new(&bus, true);
    let mut image = vec![0; bus.signals.len()];
    let mut steps = Ports::new(&bus);
    let mut times = Vec::with_capacity(CYCLES);
    // The clock's own time, taken in the same way.
    let mut clock = Vec::with_capacity(CYCLES);
    for _ in 0..CYCLES {
        let start = Instant::now();
        sim.receive();
        let now = sim.bus_time();
        sim.read_inputs(&mut image);
        let began = Instant::now();
        steps.receive(now, true, &mut image, |_| {}, |_, _| {});
        steps.send(now, true, &mut image);
        times.push(began.elapsed());
        let began = Instant::now();
        clock.push(began.elapsed());
        sim.write_outputs(&image);
        sim.send();
        if paced {
            std::thread::sleep(CYCLE.saturating_sub(start.elapsed()));
        }
    }
    println!("{ports} port(s), {each} instrument(s) each, {CYCLES} cycles, paced: {paced}");
    for (what, times) in [("port steps", &mut times), ("the clock", &mut clock)] {
        times.sort_unstable();
        let us = |n: usize| times[n].as_secs_f64() * 1e6;
        println!(
            "  {what}: median {:.2} µs, 99 % {:.2} µs, longest {:.2} µs",
            us(CYCLES / 2),
            us(CYCLES * 99 / 100),
            us(CYCLES - 1)
        );
    }
    Ok(())
}
