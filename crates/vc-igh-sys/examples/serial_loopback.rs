//! Goal 17 step 17.2 spike: the EL6021's handshake with the terminal wired
//! back on itself, transmit pair to receive pair, through raw `libethercat`
//! calls from a plain sleeping loop.
//!
//! Throwaway code. It exists to prove, before `vc-serial` is built on it,
//! that the older EL6021 (hardware 01, the `0x3003`/`0x3103` image) works
//! under the IgH master, what the control and status bits do, how many
//! cycles a message takes, and that the stored baud rate and frame are in
//! force on the line. The bits are from Beckhoff's EL600x/EL602x
//! documentation, "Control and status word", large process image.
//!
//! ```text
//! cargo run -p vc-igh-sys --features igh --example serial_loopback [cycle ms]
//! ```
//!
//! Only the EL6021 is configured, so every other terminal stays out of OP
//! with its outputs off. The loopback needs full duplex and point to point:
//! `0x4075:01` and `0x4075:04` are changed for the test and put back at the
//! end, on Ctrl-C, and on an error, but not after `kill -9`. The commands
//! that put them back by hand are printed first. Baud rate and frame are
//! only read.

use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_igh_sys as ec;

const BECKHOFF: u32 = 0x0000_0002;
const EL6021: u32 = 0x1785_3052;

/// Data bytes in the process image, each way.
const DATA: usize = 22;
/// Control or status word, then the data.
const IMAGE: usize = 2 + DATA;

const TRANSMIT_REQUEST: u16 = 1 << 0;
const RECEIVE_ACCEPTED: u16 = 1 << 1;
const INIT_REQUEST: u16 = 1 << 2;

const TRANSMIT_ACCEPTED: u16 = 1 << 0;
const RECEIVE_REQUEST: u16 = 1 << 1;
const INIT_ACCEPTED: u16 = 1 << 2;
/// Buffer full, parity, framing, overrun.
const ERRORS: u16 = 0b0111_1000;

const FEATURES: u16 = 0x4075;
const HALF_DUPLEX: u8 = 1;
const POINT_TO_POINT: u8 = 4;

const REPEATS: usize = 20;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// Releases the master on every exit path, including panics and early
/// returns.
struct Master(*mut ec::ec_master_t);

impl Master {
    fn request() -> Result<Self, String> {
        // SAFETY: no preconditions; a null return means failure.
        let master = unsafe { ec::ecrt_request_master(0) };
        if master.is_null() {
            return Err("ecrt_request_master(0) failed: is another application attached?".into());
        }
        Ok(Self(master))
    }

    /// Bus position of the only EL6021.
    fn find(&self) -> Result<u16, String> {
        let mut info = MaybeUninit::<ec::ec_master_info_t>::zeroed();
        // SAFETY: valid master, writable storage of the right type.
        if unsafe { ec::ecrt_master(self.0, info.as_mut_ptr()) } != 0 {
            return Err("ecrt_master failed".into());
        }
        // SAFETY: zero is a valid bit pattern and the call succeeded.
        let count = unsafe { info.assume_init() }.slave_count;
        let mut found = Vec::new();
        for position in 0..count as u16 {
            let mut info = MaybeUninit::<ec::ec_slave_info_t>::zeroed();
            // SAFETY: valid master, writable storage of the right type.
            if unsafe { ec::ecrt_master_get_slave(self.0, position, info.as_mut_ptr()) } != 0 {
                return Err(format!("ecrt_master_get_slave({position}) failed"));
            }
            // SAFETY: zero is a valid bit pattern and the call succeeded.
            let info = unsafe { info.assume_init() };
            if (info.vendor_id, info.product_code) == (BECKHOFF, EL6021) {
                found.push(position);
            }
        }
        match found[..] {
            [position] => Ok(position),
            _ => Err(format!("expected one EL6021, found {}", found.len())),
        }
    }

    /// Blocking CoE read of up to two bytes. Before activation only.
    fn read(&self, slave: u16, index: u16, sub: u8) -> Result<u16, String> {
        let (mut data, mut size, mut abort) = ([0u8; 2], 0usize, 0u32);
        // SAFETY: valid master; every pointer is to a live local, and the
        // buffer's size is passed with it.
        let code = unsafe {
            ec::ecrt_master_sdo_upload(
                self.0,
                slave,
                index,
                sub,
                data.as_mut_ptr(),
                data.len(),
                &raw mut size,
                &raw mut abort,
            )
        };
        if code != 0 {
            return Err(format!(
                "reading {index:#06x}:{sub:02x}: {code}, abort {abort:#x}"
            ));
        }
        Ok(u16::from_le_bytes(data))
    }

    /// Blocking CoE write of one byte. Before activation only.
    fn write(&self, slave: u16, index: u16, sub: u8, value: u8) -> Result<(), String> {
        let mut abort = 0u32;
        // SAFETY: valid master; `value` and `abort` outlive the call.
        let code = unsafe {
            ec::ecrt_master_sdo_download(
                self.0,
                slave,
                index,
                sub,
                &raw const value,
                1,
                &raw mut abort,
            )
        };
        if code != 0 {
            return Err(format!(
                "writing {index:#06x}:{sub:02x} = {value}: {code}, abort {abort:#x}"
            ));
        }
        Ok(())
    }
}

impl Drop for Master {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful `ecrt_request_master`
        // and is released exactly once, here.
        unsafe { ec::ecrt_release_master(self.0) };
    }
}

/// The two feature bits as found, put back when dropped. Declared before
/// the test's master, so it is dropped after that master is released.
struct Restore {
    slave: u16,
    half_duplex: u8,
    point_to_point: u8,
}

impl Restore {
    fn run(&self) -> Result<(), String> {
        let master = Master::request()?;
        let mut last = Ok(());
        // The slave has just left OP; its mailbox may need a moment.
        for _ in 0..20 {
            last = self.once(&master);
            if last.is_ok() {
                return last;
            }
            sleep(Duration::from_millis(250));
        }
        last
    }

    fn once(&self, master: &Master) -> Result<(), String> {
        for (sub, value) in [
            (HALF_DUPLEX, self.half_duplex),
            (POINT_TO_POINT, self.point_to_point),
        ] {
            master.write(self.slave, FEATURES, sub, value)?;
            let now = master.read(self.slave, FEATURES, sub)?;
            if now != u16::from(value) {
                return Err(format!("0x4075:{sub:02x} reads {now}, not {value}"));
            }
        }
        Ok(())
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        match self.run() {
            Ok(()) => println!(
                "settings put back: half duplex {}, point to point {}",
                self.half_duplex, self.point_to_point
            ),
            Err(e) => eprintln!("SETTINGS NOT PUT BACK ({e}): use the commands above"),
        }
    }
}

/// The activated bus: the EL6021's image, exchanged once a cycle.
struct Port<'a> {
    master: &'a Master,
    domain: *mut ec::ec_domain_t,
    data: *mut u8,
    output: usize,
    input: usize,
    cycle: Duration,
    next: Instant,
    /// Cycles run.
    count: u64,
    control: u16,
    out: [u8; DATA],
    status: u16,
    received: [u8; DATA],
    complete: bool,
    /// Every error bit seen since the start.
    errors: u16,
}

impl Port<'_> {
    /// One cycle: receive, take the inputs, write the outputs, send. What
    /// is set in `control` and `out` before the call goes out with it.
    fn step(&mut self) -> Result<(), String> {
        if STOP.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        self.next += self.cycle;
        sleep(self.next.saturating_duration_since(Instant::now()));
        let mut state = ec::ec_domain_state_t::default();
        let mut image = [0u8; IMAGE];
        let mut frame = [0u8; IMAGE];
        frame[..2].copy_from_slice(&self.control.to_le_bytes());
        frame[2..].copy_from_slice(&self.out);
        // SAFETY: master and domain are valid and activated; `data` points
        // to the domain's memory until the master is released, and both
        // offsets plus `IMAGE` were checked against its size. This thread
        // is the only one touching the master.
        unsafe {
            ec::ecrt_master_receive(self.master.0);
            ec::ecrt_domain_process(self.domain);
            ec::ecrt_domain_state(self.domain, &raw mut state);
            image
                .as_mut_ptr()
                .copy_from_nonoverlapping(self.data.add(self.input), IMAGE);
            self.data
                .add(self.output)
                .copy_from_nonoverlapping(frame.as_ptr(), IMAGE);
            ec::ecrt_domain_queue(self.domain);
            ec::ecrt_master_send(self.master.0);
        }
        self.count += 1;
        self.complete = state.wc_state == ec::EC_WC_COMPLETE;
        if self.complete {
            self.status = u16::from_le_bytes([image[0], image[1]]);
            self.received.copy_from_slice(&image[2..]);
            self.errors |= self.status & ERRORS;
        }
        Ok(())
    }

    /// Step until `done`, or fail after `limit`.
    fn until(
        &mut self,
        what: &str,
        limit: Duration,
        done: impl Fn(&Self) -> bool,
    ) -> Result<u64, String> {
        let (from, start) = (self.count, Instant::now());
        loop {
            self.step()?;
            if self.complete && done(self) {
                return Ok(self.count - from);
            }
            if start.elapsed() > limit {
                return Err(format!(
                    "{what}: nothing in {limit:?}; control {:#018b}, status {:#018b}, \
                     process data {}",
                    self.control,
                    self.status,
                    if self.complete { "complete" } else { "missing" }
                ));
            }
        }
    }

    /// Send `message` and collect what comes back. Returns cycles until the
    /// first transmit accepted, the first receive request, and the last
    /// byte; the pieces it came in; and the time from request to last byte.
    fn exchange(&mut self, message: &[u8]) -> Result<Exchange, String> {
        let (from, start) = (self.count, Instant::now());
        let mut chunks = message.chunks(DATA);
        let mut waiting = false;
        let mut accepted = None;
        let mut first = None;
        let mut pieces = Vec::new();
        let mut back = Vec::new();
        while back.len() < message.len() {
            if !waiting && let Some(chunk) = chunks.next() {
                self.out[..chunk.len()].copy_from_slice(chunk);
                self.control = (self.control & 0x00ff) | (chunk.len() as u16) << 8;
                self.control ^= TRANSMIT_REQUEST;
                waiting = true;
            }
            self.step()?;
            if self.complete {
                let toggled = |c: u16, s: u16| (self.control & c != 0) == (self.status & s != 0);
                let sent = toggled(TRANSMIT_REQUEST, TRANSMIT_ACCEPTED);
                let news = !toggled(RECEIVE_ACCEPTED, RECEIVE_REQUEST);
                if waiting && sent {
                    waiting = false;
                    accepted.get_or_insert(self.count - from);
                }
                if news {
                    first.get_or_insert(self.count - from);
                    let n = usize::from(self.status >> 8).min(DATA);
                    pieces.push(n);
                    back.extend_from_slice(&self.received[..n]);
                    self.control ^= RECEIVE_ACCEPTED;
                }
            }
            if start.elapsed() > Duration::from_secs(2) {
                return Err(format!(
                    "{} bytes sent, {} back in 2 s; accepted after {accepted:?} cycles, \
                     control {:#018b}, status {:#018b}",
                    message.len(),
                    back.len(),
                    self.control,
                    self.status
                ));
            }
        }
        let time = start.elapsed();
        if back != message {
            return Err(format!("sent {message:02x?}, got {back:02x?}"));
        }
        Ok(Exchange {
            accepted: accepted.unwrap_or(0),
            first: first.unwrap_or(0),
            last: self.count - from,
            pieces,
            time,
        })
    }
}

struct Exchange {
    accepted: u64,
    first: u64,
    last: u64,
    pieces: Vec<usize>,
    time: Duration,
}

/// The control or status word, then 22 bytes: `index:01`, `index:02` to
/// `index:17`.
fn entries(index: u16) -> [ec::ec_pdo_entry_info_t; 1 + DATA] {
    std::array::from_fn(|n| ec::ec_pdo_entry_info_t {
        index,
        subindex: 1 + n as u8,
        bit_length: if n == 0 { 16 } else { 8 },
    })
}

/// Byte offset of the word, after checking that the data follows it.
fn register(
    config: *mut ec::ec_slave_config_t,
    domain: *mut ec::ec_domain_t,
    index: u16,
) -> Result<usize, String> {
    let offset = |sub: u8| {
        let mut bit = 0;
        // SAFETY: `config` and `domain` belong to the same, not yet
        // activated master; `bit` is writable for the call.
        let at = unsafe {
            ec::ecrt_slave_config_reg_pdo_entry(config, index, sub, domain, &raw mut bit)
        };
        if at < 0 || bit != 0 {
            return Err(format!(
                "registering {index:#06x}:{sub:02x}: {at} bit {bit}"
            ));
        }
        Ok(at as usize)
    };
    let at = offset(1)?;
    for n in 0..DATA {
        if offset(2 + n as u8)? != at + 2 + n {
            return Err(format!("{index:#06x}: the data bytes are not in a row"));
        }
    }
    Ok(at)
}

fn main() -> Result<(), String> {
    let cycle: u64 = match std::env::args().nth(1) {
        Some(arg) => arg.parse().map_err(|_| format!("bad cycle `{arg}`"))?,
        None => 10,
    };
    if !(1..=100).contains(&cycle) {
        return Err("the cycle is 1 to 100 ms".into());
    }
    let cycle = Duration::from_millis(cycle);

    // SAFETY: `on_signal` only stores to an atomic, which is
    // async-signal-safe, and has the signature `signal` expects.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }

    // Settings, before activation: these calls block.
    let (slave, _restore) = {
        let master = Master::request()?;
        let slave = master.find()?;
        let baud = master.read(slave, 0x4073, 0)?;
        let frame = master.read(slave, 0x4074, 0)?;
        let half_duplex = master.read(slave, FEATURES, HALF_DUPLEX)? as u8;
        let point_to_point = master.read(slave, FEATURES, POINT_TO_POINT)? as u8;
        println!(
            "EL6021 at position {slave}: baud rate {baud}, frame {frame}, \
             half duplex {half_duplex}, point to point {point_to_point}"
        );
        println!("to put the settings back by hand:");
        for (sub, value) in [(HALF_DUPLEX, half_duplex), (POINT_TO_POINT, point_to_point)] {
            println!("  ethercat download -p {slave} 0x4075 {sub} {value} --type bool");
        }
        let restore = Restore {
            slave,
            half_duplex,
            point_to_point,
        };
        let changed = master
            .write(slave, FEATURES, HALF_DUPLEX, 0)
            .and_then(|()| master.write(slave, FEATURES, POINT_TO_POINT, 1));
        drop(master);
        changed?;
        (slave, restore)
    };

    let master = Master::request()?;
    // SAFETY: valid master, not yet activated.
    let domain = unsafe { ec::ecrt_master_create_domain(master.0) };
    if domain.is_null() {
        return Err("ecrt_master_create_domain failed".into());
    }
    // SAFETY: valid master, not yet activated.
    let config = unsafe { ec::ecrt_master_slave_config(master.0, 0, slave, BECKHOFF, EL6021) };
    if config.is_null() {
        return Err("ecrt_master_slave_config failed".into());
    }
    let (out_entries, in_entries) = (entries(0x3003), entries(0x3103));
    let pdo = |index, entries: &[ec::ec_pdo_entry_info_t; 1 + DATA]| ec::ec_pdo_info_t {
        index,
        n_entries: entries.len() as u32,
        entries: entries.as_ptr(),
    };
    let (out_pdo, in_pdo) = (pdo(0x1602, &out_entries), pdo(0x1a02, &in_entries));
    let sync = |index, dir, pdo: *const ec::ec_pdo_info_t| ec::ec_sync_info_t {
        index,
        dir,
        n_pdos: 1,
        pdos: pdo,
        watchdog_mode: ec::EC_WD_DISABLE,
    };
    let syncs = [
        sync(2, ec::EC_DIR_OUTPUT, &raw const out_pdo),
        sync(3, ec::EC_DIR_INPUT, &raw const in_pdo),
        ec::ec_sync_info_t {
            index: 0xff,
            ..Default::default()
        },
    ];
    // SAFETY: `config` is valid; the PDOs and entries `syncs` points to
    // outlive the call, and the list ends with index 0xff.
    let code = unsafe { ec::ecrt_slave_config_pdos(config, ec::EC_END, syncs.as_ptr()) };
    if code != 0 {
        return Err(format!("ecrt_slave_config_pdos failed: {code}"));
    }
    let output = register(config, domain, 0x3003)?;
    let input = register(config, domain, 0x3103)?;
    // SAFETY: valid, fully configured master.
    let code = unsafe { ec::ecrt_master_activate(master.0) };
    if code != 0 {
        return Err(format!("ecrt_master_activate failed: {code}"));
    }
    // SAFETY: the domain belongs to the activated master.
    let (data, size) = unsafe { (ec::ecrt_domain_data(domain), ec::ecrt_domain_size(domain)) };
    if data.is_null() || output + IMAGE > size || input + IMAGE > size {
        return Err(format!("the image does not fit a domain of {size} bytes"));
    }

    let mut port = Port {
        master: &master,
        domain,
        data,
        output,
        input,
        cycle,
        next: Instant::now(),
        count: 0,
        control: 0,
        out: [0; DATA],
        status: 0,
        received: [0; DATA],
        complete: false,
        errors: 0,
    };
    let limit = Duration::from_secs(10);
    let cycles = port.until("reaching OP", limit, |_| true)?;
    println!(
        "process data complete after {cycles} cycles of {cycle:?}; status {:#018b}",
        port.status
    );

    // The settings are loaded by this handshake.
    port.control = INIT_REQUEST;
    let on = port.until("init accepted", limit, |p| p.status & INIT_ACCEPTED != 0)?;
    port.control = 0;
    let off = port.until("init released", limit, |p| p.status & INIT_ACCEPTED == 0)?;
    println!(
        "init: accepted after {on} cycles, ready after {off} more; status {:#018b}",
        port.status
    );
    port.errors = 0;

    println!("bytes  accepted  first back  last back  time to last (ms: min mean max)  pieces");
    for length in [1, 8, 15, 22, 110] {
        let (mut runs, mut times) = (Vec::new(), Vec::new());
        for run in 0..REPEATS {
            let message: Vec<u8> = (0..length).map(|n| (n * 37 + run * 11) as u8).collect();
            let done = port.exchange(&message)?;
            times.push(done.time.as_secs_f64() * 1e3);
            runs.push(done);
            // A quiet line between two messages.
            for _ in 0..5 {
                port.step()?;
            }
        }
        let range = |f: fn(&Exchange) -> u64| {
            let all = runs.iter().map(f);
            let (lo, hi) = (all.clone().min().unwrap_or(0), all.max().unwrap_or(0));
            format!("{lo}-{hi}")
        };
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let lo = times.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = times.iter().copied().fold(0.0, f64::max);
        println!(
            "{length:5}  {:>8}  {:>10}  {:>9}  {lo:9.1} {mean:7.1} {hi:7.1}            {:?}",
            range(|r| r.accepted),
            range(|r| r.first),
            range(|r| r.last),
            runs.last().map(|r| &r.pieces),
        );
    }
    println!(
        "every byte came back; error bits seen: {:#06x}; {} cycles",
        port.errors, port.count
    );
    Ok(())
}
