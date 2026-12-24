/// Everything that can go wrong while bringing the bus up. Nothing in the
/// cyclic path returns an error; problems there show up in
/// [`vc_api::BusState`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "libethercat interface version {library:#x} does not match the ecrt.h \
         the bindings were built from ({header:#x}); rebuild after updating IgH"
    )]
    VersionMismatch { library: u32, header: u32 },

    #[error(
        "could not open EtherCAT master {index}: is the `ethercat` service \
         running, /dev/EtherCAT{index} accessible to this user (group \
         `vacuumcore`), and no other application attached?"
    )]
    RequestMaster { index: u32 },

    #[error("the EtherCAT port has no link: check the cable to the coupler")]
    LinkDown,

    #[error(
        "the bus does not match the bus file ({differences} difference{}):\n{table}",
        if *differences == 1 { "" } else { "s" }
    )]
    BusMismatch { differences: usize, table: String },

    #[error(
        "serial port `{port}` (position {position}): {problems}. VacuumCore does not \
         write these settings; with the program stopped, set the terminal once:\n{commands}\n\
         or correct what the bus file asks for"
    )]
    PortSettings {
        port: String,
        position: u16,
        problems: String,
        commands: String,
    },

    #[error("{call} failed: {}", std::io::Error::from_raw_os_error(-code))]
    Call { call: String, code: i32 },

    #[error("{call} failed")]
    Null { call: String },

    #[error("{0}")]
    Layout(String),
}
