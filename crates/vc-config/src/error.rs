/// A problem in a catalogue file or a bus file. `file` is the name the
/// text was loaded under; `problem` names the slave, signal, or field.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("catalogue file {file}: {problem}")]
    Catalogue { file: String, problem: String },

    #[error("bus file {file}: {problem}")]
    Bus { file: String, problem: String },

    #[error("device file {file}: {problem}")]
    Devices { file: String, problem: String },

    #[error("behavior file {file}: {problem}")]
    Behaviors { file: String, problem: String },

    #[error("layout file {file}: {problem}")]
    Layout { file: String, problem: String },

    #[error("could not read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}
