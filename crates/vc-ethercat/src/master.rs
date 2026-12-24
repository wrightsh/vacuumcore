//! Safe wrapper over the parts of `libethercat` VacuumCore uses.
//!
//! The only module in this crate with `unsafe` (decision D18). The rules
//! that make it sound:
//!
//! - Every raw pointer comes from a successful `libethercat` call on the
//!   master this struct owns, and lives until that master is released in
//!   [`Master`]'s `Drop`, which happens exactly once.
//! - Domains and slave configurations are referred to by index into this
//!   master's own lists, so a handle can never reach another master's
//!   objects. An out-of-range index is an error at configuration time and a
//!   no-op in the cycle.
//! - The process-data slices handed out by [`ActiveMaster`] borrow the
//!   master. The kernel changes that memory only inside the
//!   receive/process/queue/send calls, which take `&mut self`, so no slice
//!   is alive while it changes.

use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use vc_api::SlaveState;
use vc_config::{Direction, ParamDef, ParamType, Sdo, TerminalType};
use vc_igh_sys as ec;

use crate::check::SlaveIdentity;
use crate::error::Error;
use crate::state::{MasterState, WcState};

/// A process-data domain of one master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomainId(usize);

/// A slave configuration of one master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlaveConfigId(usize);

/// Where a registered PDO entry sits in its domain's process data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryOffset {
    pub byte: usize,
    pub bit: u8,
}

/// A requested, not yet activated master: discovery and configuration.
///
/// Dropping it releases the master, which also undoes an activation and
/// takes the slaves out of OP.
#[derive(Debug)]
pub struct Master {
    raw: NonNull<ec::ec_master_t>,
    domains: Vec<NonNull<ec::ec_domain_t>>,
    configs: Vec<NonNull<ec::ec_slave_config_t>>,
}

// SAFETY: `libethercat` keeps no thread-local state; a master is a file
// descriptor plus plain memory. `Master` is not `Sync` and every call goes
// through `&self`/`&mut self`, so it is used from one thread at a time.
unsafe impl Send for Master {}

impl Drop for Master {
    fn drop(&mut self) {
        // SAFETY: `raw` came from `ecrt_request_master` and is released
        // exactly once, here. Domain and config pointers die with it and
        // are dropped alongside.
        unsafe { ec::ecrt_release_master(self.raw.as_ptr()) };
    }
}

fn check(call: impl FnOnce() -> String, code: c_int) -> Result<(), Error> {
    if code < 0 {
        Err(Error::Call { call: call(), code })
    } else {
        Ok(())
    }
}

impl Master {
    /// Attach to master `index` (`/dev/EtherCAT<index>`), after checking
    /// that the linked library matches the header.
    pub fn request(index: u32) -> Result<Self, Error> {
        // SAFETY: no preconditions; returns a constant.
        let library = unsafe { ec::ecrt_version_magic() };
        if library != ec::VERSION_MAGIC {
            return Err(Error::VersionMismatch {
                library,
                header: ec::VERSION_MAGIC,
            });
        }
        // SAFETY: no preconditions; null means failure.
        let raw = unsafe { ec::ecrt_request_master(index) };
        let raw = NonNull::new(raw).ok_or(Error::RequestMaster { index })?;
        Ok(Self {
            raw,
            domains: Vec::new(),
            configs: Vec::new(),
        })
    }

    /// Number of slaves found by the master's last bus scan, and whether
    /// the port has a link.
    pub fn info(&self) -> Result<(u32, bool), Error> {
        let mut info = MaybeUninit::<ec::ec_master_info_t>::zeroed();
        // SAFETY: valid master; `info` is writable storage of the right type.
        let code = unsafe { ec::ecrt_master(self.raw.as_ptr(), info.as_mut_ptr()) };
        check(|| "ecrt_master".into(), code)?;
        // SAFETY: zero is a valid bit pattern for this plain C struct, and
        // the call succeeded.
        let info = unsafe { info.assume_init() };
        Ok((info.slave_count, info.link_up() != 0))
    }

    /// Identity of the slave at ring position `position`.
    pub fn slave(&self, position: u16) -> Result<SlaveIdentity, Error> {
        let mut info = MaybeUninit::<ec::ec_slave_info_t>::zeroed();
        // SAFETY: valid master; `info` is writable storage of the right type.
        let code =
            unsafe { ec::ecrt_master_get_slave(self.raw.as_ptr(), position, info.as_mut_ptr()) };
        check(|| format!("ecrt_master_get_slave({position})"), code)?;
        // SAFETY: zero is a valid bit pattern and the call succeeded.
        let info = unsafe { info.assume_init() };
        Ok(SlaveIdentity {
            position,
            vendor_id: info.vendor_id,
            product_code: info.product_code,
        })
    }

    /// Identities of every slave on the bus, in ring order.
    pub fn slaves(&self) -> Result<Vec<SlaveIdentity>, Error> {
        let (count, _) = self.info()?;
        let count = u16::try_from(count)
            .map_err(|_| Error::Layout(format!("{count} slaves is more than EtherCAT allows")))?;
        (0..count).map(|position| self.slave(position)).collect()
    }

    /// Read an object of the slave at `position` by CoE. Blocks until the
    /// slave has answered: at startup only.
    pub fn upload(&self, position: u16, def: &ParamDef) -> Result<u32, Error> {
        let what = || {
            format!(
                "reading {:#06x}:{:02x} of the slave at position {position}",
                def.index, def.subindex
            )
        };
        let expected = match def.ty {
            ParamType::U8 => 1,
            ParamType::U16 => 2,
            ParamType::U32 => 4,
        };
        let (mut data, mut size, mut abort) = ([0u8; 4], 0usize, 0u32);
        // SAFETY: valid master; every pointer is to a live local, and the
        // buffer's size is passed with it.
        let code = unsafe {
            ec::ecrt_master_sdo_upload(
                self.raw.as_ptr(),
                position,
                def.index,
                def.subindex,
                data.as_mut_ptr(),
                data.len(),
                &raw mut size,
                &raw mut abort,
            )
        };
        check(what, code)?;
        if size != expected {
            return Err(Error::Layout(format!(
                "{}: {size} bytes came, not {expected}",
                what()
            )));
        }
        Ok(u32::from_le_bytes(data))
    }

    pub fn create_domain(&mut self) -> Result<DomainId, Error> {
        // SAFETY: valid master, not yet activated (activation consumes self).
        let raw = unsafe { ec::ecrt_master_create_domain(self.raw.as_ptr()) };
        let raw = NonNull::new(raw).ok_or_else(|| Error::Null {
            call: "ecrt_master_create_domain".into(),
        })?;
        self.domains.push(raw);
        Ok(DomainId(self.domains.len() - 1))
    }

    /// Configure the slave at `position` as `terminal`, including its sync
    /// managers and PDO assignment. The master checks the identity when the
    /// bus comes up and refuses a slave that does not match. A terminal
    /// without process data (a coupler) gets a configuration too, so the
    /// master takes it to OP.
    pub fn configure(
        &mut self,
        position: u16,
        terminal: &TerminalType,
    ) -> Result<SlaveConfigId, Error> {
        let name = &terminal.name;
        // SAFETY: valid master, not yet activated.
        let raw = unsafe {
            ec::ecrt_master_slave_config(
                self.raw.as_ptr(),
                0,
                position,
                terminal.vendor_id,
                terminal.product_code,
            )
        };
        let raw = NonNull::new(raw).ok_or_else(|| Error::Null {
            call: format!("configuring {name} at position {position}"),
        })?;
        self.configs.push(raw);

        if !terminal.syncs.is_empty() {
            // The C structs point into each other: build entries, then
            // PDOs, then sync managers, and never grow a vector after a
            // pointer into it has been taken.
            let entries: Vec<ec::ec_pdo_entry_info_t> = terminal
                .syncs
                .iter()
                .flat_map(|sm| &sm.pdos)
                .flat_map(|pdo| &pdo.entries)
                .map(|e| ec::ec_pdo_entry_info_t {
                    index: e.index,
                    subindex: e.subindex,
                    bit_length: e.bit_length,
                })
                .collect();
            let mut pdos = Vec::new();
            let mut next_entry = 0;
            for pdo in terminal.syncs.iter().flat_map(|sm| &sm.pdos) {
                pdos.push(ec::ec_pdo_info_t {
                    index: pdo.index,
                    n_entries: c_count(pdo.entries.len())?,
                    entries: entries[next_entry..].as_ptr(),
                });
                next_entry += pdo.entries.len();
            }
            let mut syncs = Vec::new();
            let mut next_pdo = 0;
            for sm in &terminal.syncs {
                syncs.push(ec::ec_sync_info_t {
                    index: sm.index,
                    dir: match sm.direction {
                        Direction::Input => ec::EC_DIR_INPUT,
                        Direction::Output => ec::EC_DIR_OUTPUT,
                    },
                    n_pdos: c_count(sm.pdos.len())?,
                    pdos: pdos[next_pdo..].as_ptr(),
                    watchdog_mode: if sm.watchdog {
                        ec::EC_WD_ENABLE
                    } else {
                        ec::EC_WD_DISABLE
                    },
                });
                next_pdo += sm.pdos.len();
            }
            // SAFETY: `raw` is a config of this unactivated master. `syncs`
            // holds `syncs.len()` elements, and every PDO and entry pointer
            // in it points into `pdos` / `entries` with the stated counts.
            // All three vectors outlive the call; the library copies them.
            let code = unsafe {
                ec::ecrt_slave_config_pdos(raw.as_ptr(), c_count(syncs.len())?, syncs.as_ptr())
            };
            check(|| format!("{name}: setting the PDO configuration"), code)?;
        }
        Ok(SlaveConfigId(self.configs.len() - 1))
    }

    /// Queue a CoE write for the slave, made by the master whenever it
    /// configures the slave (at activation and after the slave comes back).
    pub fn sdo(&mut self, config: SlaveConfigId, sdo: &Sdo) -> Result<(), Error> {
        let what = || {
            format!(
                "queueing SDO {:#06x}:{:02x} = {}",
                sdo.index, sdo.subindex, sdo.value
            )
        };
        let Some(sc) = self.configs.get(config.0) else {
            return Err(Error::Layout(format!("{}: unknown config", what())));
        };
        let too_big = || Error::Layout(format!("{}: value too large", what()));
        let (sc, index, sub) = (sc.as_ptr(), sdo.index, sdo.subindex);
        // SAFETY: `sc` is a config of this unactivated master; the value is
        // passed by value.
        let code = match sdo.ty {
            ParamType::U8 => {
                let v = u8::try_from(sdo.value).map_err(|_| too_big())?;
                unsafe { ec::ecrt_slave_config_sdo8(sc, index, sub, v) }
            }
            ParamType::U16 => {
                let v = u16::try_from(sdo.value).map_err(|_| too_big())?;
                unsafe { ec::ecrt_slave_config_sdo16(sc, index, sub, v) }
            }
            ParamType::U32 => unsafe { ec::ecrt_slave_config_sdo32(sc, index, sub, sdo.value) },
        };
        check(what, code)
    }

    /// Register PDO entry `index:subindex` of a configured slave in a
    /// domain.
    pub fn register(
        &mut self,
        config: SlaveConfigId,
        index: u16,
        subindex: u8,
        domain: DomainId,
    ) -> Result<EntryOffset, Error> {
        let what = || format!("registering entry {index:#06x}:{subindex:02x}");
        let (Some(sc), Some(d)) = (self.configs.get(config.0), self.domains.get(domain.0)) else {
            return Err(Error::Layout(format!(
                "{}: unknown config or domain",
                what()
            )));
        };
        let mut bit: std::ffi::c_uint = 0;
        // SAFETY: `sc` and `d` belong to this unactivated master; `bit` is
        // writable for the duration of the call.
        let offset = unsafe {
            ec::ecrt_slave_config_reg_pdo_entry(
                sc.as_ptr(),
                index,
                subindex,
                d.as_ptr(),
                &raw mut bit,
            )
        };
        check(what, offset)?;
        Ok(EntryOffset {
            byte: usize::try_from(offset).unwrap_or(0),
            bit: u8::try_from(bit).map_err(|_| Error::Layout(format!("{}: bit {bit}", what())))?,
        })
    }

    /// Activate the configuration. From here on the application must
    /// exchange process data cyclically.
    pub fn activate(self) -> Result<ActiveMaster, Error> {
        // SAFETY: valid, configured master.
        let code = unsafe { ec::ecrt_master_activate(self.raw.as_ptr()) };
        check(|| "ecrt_master_activate".into(), code)?;

        let mut domains = Vec::with_capacity(self.domains.len());
        for (n, d) in self.domains.iter().enumerate() {
            // SAFETY: the domain belongs to this master, now activated, so
            // the process data is mapped.
            let (data, len) = unsafe {
                (
                    ec::ecrt_domain_data(d.as_ptr()),
                    ec::ecrt_domain_size(d.as_ptr()),
                )
            };
            let data = NonNull::new(data).ok_or_else(|| Error::Null {
                call: format!("ecrt_domain_data(domain {n})"),
            })?;
            domains.push(ActiveDomain { raw: *d, data, len });
        }
        Ok(ActiveMaster {
            master: self,
            domains,
        })
    }
}

fn c_count(n: usize) -> Result<std::ffi::c_uint, Error> {
    std::ffi::c_uint::try_from(n).map_err(|_| Error::Layout(format!("{n} items is too many")))
}

#[derive(Debug)]
struct ActiveDomain {
    raw: NonNull<ec::ec_domain_t>,
    /// Process data mapped by the library, `len` bytes, valid until the
    /// master is released.
    data: NonNull<u8>,
    len: usize,
}

/// An activated master: the cyclic process-data exchange.
///
/// Per cycle: [`receive`](Self::receive), [`process`](Self::process) each
/// domain, read and write [`data`](Self::data_mut), [`queue`](Self::queue)
/// each domain, [`send`](Self::send). None of these allocate. Errors from
/// the cyclic calls are not returned; they show up in
/// [`master_state`](Self::master_state) and [`domain_state`](Self::domain_state).
#[derive(Debug)]
pub struct ActiveMaster {
    // Released (and deactivated) when dropped.
    master: Master,
    domains: Vec<ActiveDomain>,
}

// SAFETY: as for `Master`; the mapped process data is plain memory owned by
// the master, reachable only through `&self`/`&mut self`.
unsafe impl Send for ActiveMaster {}

impl ActiveMaster {
    fn raw(&self) -> *mut ec::ec_master_t {
        self.master.raw.as_ptr()
    }

    /// Fetch received frames.
    pub fn receive(&mut self) {
        // SAFETY: activated master, used from this thread only.
        unsafe { ec::ecrt_master_receive(self.raw()) };
    }

    /// Send queued datagrams.
    pub fn send(&mut self) {
        // SAFETY: activated master, used from this thread only.
        unsafe { ec::ecrt_master_send(self.raw()) };
    }

    /// Evaluate the domain's received datagrams into its process data.
    pub fn process(&mut self, domain: DomainId) {
        if let Some(d) = self.domains.get(domain.0) {
            // SAFETY: the domain belongs to this activated master.
            unsafe { ec::ecrt_domain_process(d.raw.as_ptr()) };
        }
    }

    /// Queue the domain's process data for the next `send`.
    pub fn queue(&mut self, domain: DomainId) {
        if let Some(d) = self.domains.get(domain.0) {
            // SAFETY: the domain belongs to this activated master.
            unsafe { ec::ecrt_domain_queue(d.raw.as_ptr()) };
        }
    }

    /// The domain's process data. Empty for an unknown domain.
    pub fn data(&self, domain: DomainId) -> &[u8] {
        match self.domains.get(domain.0) {
            // SAFETY: `data` points to `len` mapped bytes that live as long
            // as the master; the kernel only writes them during calls that
            // need `&mut self`, which this borrow excludes.
            Some(d) => unsafe { std::slice::from_raw_parts(d.data.as_ptr(), d.len) },
            None => &[],
        }
    }

    /// The domain's process data, writable. Empty for an unknown domain.
    pub fn data_mut(&mut self, domain: DomainId) -> &mut [u8] {
        match self.domains.get(domain.0) {
            // SAFETY: as for `data`, and `&mut self` makes this the only
            // live reference to the memory.
            Some(d) => unsafe { std::slice::from_raw_parts_mut(d.data.as_ptr(), d.len) },
            None => &mut [],
        }
    }

    /// The master's view of the bus. All zero if it cannot be read.
    pub fn master_state(&self) -> MasterState {
        let mut s = ec::ec_master_state_t::default();
        // SAFETY: valid master, writable state struct.
        let code = unsafe { ec::ecrt_master_state(self.raw(), &raw mut s) };
        if code < 0 {
            return MasterState::default();
        }
        MasterState {
            slaves_responding: s.slaves_responding,
            al_states: u8::try_from(s.al_states()).unwrap_or(0),
            link_up: s.link_up() != 0,
        }
    }

    /// The state of a configured slave. Unknown (all false) if it cannot
    /// be read.
    pub fn slave_state(&self, config: SlaveConfigId) -> SlaveState {
        let Some(sc) = self.master.configs.get(config.0) else {
            return SlaveState::default();
        };
        let mut s = ec::ec_slave_config_state_t::default();
        // SAFETY: the config belongs to this activated master; writable
        // state struct.
        let code = unsafe { ec::ecrt_slave_config_state(sc.as_ptr(), &raw mut s) };
        if code < 0 {
            return SlaveState::default();
        }
        SlaveState {
            online: s.online() != 0,
            operational: s.operational() != 0,
            al_state: u8::try_from(s.al_state()).unwrap_or(0) & 0x0f,
        }
    }

    /// Working-counter state from the domain's last `process`.
    pub fn domain_state(&self, domain: DomainId) -> WcState {
        let Some(d) = self.domains.get(domain.0) else {
            return WcState::Zero;
        };
        let mut s = ec::ec_domain_state_t::default();
        // SAFETY: the domain belongs to this activated master; writable
        // state struct.
        let code = unsafe { ec::ecrt_domain_state(d.raw.as_ptr(), &raw mut s) };
        match (code, s.wc_state) {
            (0.., ec::EC_WC_COMPLETE) => WcState::Complete,
            (0.., ec::EC_WC_INCOMPLETE) => WcState::Incomplete,
            _ => WcState::Zero,
        }
    }
}
