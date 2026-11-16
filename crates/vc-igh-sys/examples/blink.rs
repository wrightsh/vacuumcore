//! Goal 1 step 1.2 spike: blink EL2008 output 1 at 1 Hz through raw
//! `libethercat` calls, from a plain sleeping loop.
//!
//! Throwaway code. It exists to prove the bindings, the PDO configuration
//! from the Goal 1 plan, and the link between library and kernel modules.
//! The real backend (step 1.6) lives in `vc-ethercat`.
//!
//! ```text
//! cargo run -p vc-igh-sys --features igh --example blink [seconds]
//! ```
//!
//! Runs for `seconds` (default 20) or until Ctrl-C. Either way output 1 is
//! switched off and a few more frames are sent before the master is released.

use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use vc_igh_sys as ec;

const BECKHOFF: u32 = 0x0000_0002;
const EL1008: u32 = 0x03f0_3052;
const EL2008: u32 = 0x07d8_3052;

const CYCLE: Duration = Duration::from_millis(10);
/// 1 Hz at a 10 ms cycle: 50 cycles on, 50 cycles off.
const HALF_PERIOD_CYCLES: u64 = 50;
const SHUTDOWN_CYCLES: u64 = 10;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// Releases the master on every exit path, including panics and early
/// returns. Releasing deactivates the bus, which takes the terminals out of
/// OP and with that switches the outputs off.
struct Master(*mut ec::ec_master_t);

impl Drop for Master {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful `ecrt_request_master`
        // and is released exactly once, here.
        unsafe { ec::ecrt_release_master(self.0) };
    }
}

/// One-bit entries `first_entry + 0x10 * n`, subindex 1, for n in 0..8.
fn entries(first_entry: u16) -> [ec::ec_pdo_entry_info_t; 8] {
    std::array::from_fn(|n| ec::ec_pdo_entry_info_t {
        index: first_entry + 0x10 * n as u16,
        subindex: 1,
        bit_length: 1,
    })
}

/// PDOs `first_pdo + n`, each mapping the matching entry.
fn pdos(first_pdo: u16, entries: &[ec::ec_pdo_entry_info_t; 8]) -> [ec::ec_pdo_info_t; 8] {
    std::array::from_fn(|n| ec::ec_pdo_info_t {
        index: first_pdo + n as u16,
        n_entries: 1,
        entries: &raw const entries[n],
    })
}

/// Sync manager 0 with the given PDOs, terminated by an `0xff` entry.
fn syncs(
    dir: ec::ec_direction_t,
    pdos: &[ec::ec_pdo_info_t; 8],
    watchdog_mode: ec::ec_watchdog_mode_t,
) -> [ec::ec_sync_info_t; 2] {
    [
        ec::ec_sync_info_t {
            index: 0,
            dir,
            n_pdos: 8,
            pdos: pdos.as_ptr(),
            watchdog_mode,
        },
        ec::ec_sync_info_t {
            index: 0xff,
            ..Default::default()
        },
    ]
}

/// Bus position of the only slave with this product code.
fn find(master: &Master, slave_count: u32, product_code: u32, name: &str) -> Result<u16, String> {
    let mut found = Vec::new();
    for position in 0..slave_count as u16 {
        let mut info = MaybeUninit::<ec::ec_slave_info_t>::zeroed();
        // SAFETY: the master is valid and `info` points to writable storage
        // of the right type; the call fills it in on success.
        let result = unsafe { ec::ecrt_master_get_slave(master.0, position, info.as_mut_ptr()) };
        if result != 0 {
            return Err(format!(
                "ecrt_master_get_slave({position}) failed: {result}"
            ));
        }
        // SAFETY: zero is a valid bit pattern for this plain C struct and
        // the call above succeeded.
        let info = unsafe { info.assume_init() };
        if info.vendor_id == BECKHOFF && info.product_code == product_code {
            found.push(position);
        }
    }
    match found[..] {
        [position] => Ok(position),
        _ => Err(format!(
            "expected exactly one {name} on the bus, found {}",
            found.len()
        )),
    }
}

/// Configures one terminal and returns the byte offset of its eight bits in
/// the domain's process data.
fn configure(
    master: &Master,
    domain: *mut ec::ec_domain_t,
    position: u16,
    product_code: u32,
    syncs: &[ec::ec_sync_info_t; 2],
    first_entry: u16,
    name: &str,
) -> Result<usize, String> {
    // SAFETY: the master is valid and not yet activated.
    let config =
        unsafe { ec::ecrt_master_slave_config(master.0, 0, position, BECKHOFF, product_code) };
    if config.is_null() {
        return Err(format!("{name}: ecrt_master_slave_config failed"));
    }
    // SAFETY: `config` is valid; `syncs` and the PDO and entry arrays it
    // points to outlive this call, and the list ends with index 0xff.
    let result = unsafe { ec::ecrt_slave_config_pdos(config, ec::EC_END, syncs.as_ptr()) };
    if result != 0 {
        return Err(format!("{name}: ecrt_slave_config_pdos failed: {result}"));
    }
    let mut bit_position = 0;
    // SAFETY: `config` and `domain` belong to the same, not yet activated
    // master; `bit_position` is writable for the duration of the call.
    let offset = unsafe {
        ec::ecrt_slave_config_reg_pdo_entry(config, first_entry, 1, domain, &raw mut bit_position)
    };
    if offset < 0 {
        return Err(format!(
            "{name}: registering {first_entry:#06x}:01 failed: {offset}"
        ));
    }
    if bit_position != 0 {
        return Err(format!(
            "{name}: channel 1 is at bit {bit_position}, expected 0"
        ));
    }
    Ok(offset as usize)
}

fn main() -> Result<(), String> {
    let seconds: u64 = match std::env::args().nth(1) {
        Some(arg) => arg.parse().map_err(|_| format!("bad duration `{arg}`"))?,
        None => 20,
    };

    // SAFETY: no preconditions; returns a constant.
    let library = unsafe { ec::ecrt_version_magic() };
    if library != ec::VERSION_MAGIC {
        return Err(format!(
            "libethercat interface {library:#x} does not match ecrt.h {:#x}",
            ec::VERSION_MAGIC
        ));
    }

    // SAFETY: `on_signal` only stores to an atomic, which is
    // async-signal-safe, and has the signature `signal` expects.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }

    // SAFETY: no preconditions; a null return means failure.
    let master = unsafe { ec::ecrt_request_master(0) };
    if master.is_null() {
        return Err(
            "ecrt_request_master(0) failed: is the ethercat service running, \
                    /dev/EtherCAT0 accessible, and no other application attached?"
                .into(),
        );
    }
    let master = Master(master);

    let mut info = MaybeUninit::<ec::ec_master_info_t>::zeroed();
    // SAFETY: valid master, writable storage of the right type.
    if unsafe { ec::ecrt_master(master.0, info.as_mut_ptr()) } != 0 {
        return Err("ecrt_master failed".into());
    }
    // SAFETY: zero is a valid bit pattern and the call succeeded.
    let info = unsafe { info.assume_init() };
    println!(
        "master 0: {} slave(s), link up: {}",
        info.slave_count,
        info.link_up()
    );

    let el1008 = find(&master, info.slave_count, EL1008, "EL1008")?;
    let el2008 = find(&master, info.slave_count, EL2008, "EL2008")?;
    println!("EL1008 at position {el1008}, EL2008 at position {el2008}");

    // SAFETY: valid master, not yet activated.
    let domain = unsafe { ec::ecrt_master_create_domain(master.0) };
    if domain.is_null() {
        return Err("ecrt_master_create_domain failed".into());
    }

    let out_entries = entries(0x7000);
    let out_pdos = pdos(0x1600, &out_entries);
    let out_syncs = syncs(ec::EC_DIR_OUTPUT, &out_pdos, ec::EC_WD_ENABLE);
    let in_entries = entries(0x6000);
    let in_pdos = pdos(0x1a00, &in_entries);
    let in_syncs = syncs(ec::EC_DIR_INPUT, &in_pdos, ec::EC_WD_DISABLE);

    let out_offset = configure(
        &master, domain, el2008, EL2008, &out_syncs, 0x7000, "EL2008",
    )?;
    let in_offset = configure(&master, domain, el1008, EL1008, &in_syncs, 0x6000, "EL1008")?;

    // SAFETY: valid, fully configured master.
    let result = unsafe { ec::ecrt_master_activate(master.0) };
    if result != 0 {
        return Err(format!("ecrt_master_activate failed: {result}"));
    }
    // SAFETY: the domain belongs to the activated master.
    let data = unsafe { ec::ecrt_domain_data(domain) };
    if data.is_null() {
        return Err("ecrt_domain_data returned null".into());
    }
    // SAFETY: valid domain.
    let size = unsafe { ec::ecrt_domain_size(domain) };
    if out_offset >= size || in_offset >= size {
        return Err(format!(
            "offsets {out_offset}/{in_offset} outside domain of {size} bytes"
        ));
    }
    println!("activated: domain {size} byte(s), outputs at {out_offset}, inputs at {in_offset}");

    let run_cycles = seconds * 1000 / CYCLE.as_millis() as u64;
    let mut stop_at = run_cycles;
    let mut last_inputs = None;
    let mut cycle = 0;
    while cycle < stop_at + SHUTDOWN_CYCLES {
        if STOP.load(Ordering::Relaxed) {
            stop_at = stop_at.min(cycle);
        }
        let on = cycle < stop_at && (cycle / HALF_PERIOD_CYCLES) % 2 == 0;

        // SAFETY: master and domain are valid and activated; `data` points
        // to `size` bytes owned by the domain until the master is released,
        // and both offsets were checked against `size`. This thread is the
        // only one touching the master.
        let inputs = unsafe {
            ec::ecrt_master_receive(master.0);
            ec::ecrt_domain_process(domain);
            let inputs = data.add(in_offset).read();
            data.add(out_offset).write(u8::from(on));
            ec::ecrt_domain_queue(domain);
            ec::ecrt_master_send(master.0);
            inputs
        };

        if last_inputs != Some(inputs) {
            println!("cycle {cycle:5}: inputs {inputs:#010b}");
            last_inputs = Some(inputs);
        }
        if cycle % 100 == 0 {
            let mut domain_state = ec::ec_domain_state_t::default();
            let mut master_state = ec::ec_master_state_t::default();
            // SAFETY: valid master and domain, writable state structs.
            unsafe {
                ec::ecrt_domain_state(domain, &raw mut domain_state);
                ec::ecrt_master_state(master.0, &raw mut master_state);
            }
            println!(
                "cycle {cycle:5}: output 1 {}, working counter {} ({}), \
                 {} slave(s) responding, AL states {:#x}",
                if on { "on " } else { "off" },
                domain_state.working_counter,
                match domain_state.wc_state {
                    ec::EC_WC_COMPLETE => "complete",
                    ec::EC_WC_INCOMPLETE => "incomplete",
                    _ => "zero",
                },
                master_state.slaves_responding,
                master_state.al_states(),
            );
        }

        sleep(CYCLE);
        cycle += 1;
    }

    println!("outputs off, releasing master");
    Ok(())
}
