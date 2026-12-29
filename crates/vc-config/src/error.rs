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
    Behaviors {
        file: String,
        problem: String,
        /// Whose file, and where in it, for an editor to mark the node.
        /// `None` for a file that names no owner of this tool.
        at: Option<Box<(String, crate::BehaviorProblem)>>,
    },

    /// `settings.json` (Goal 13, D141).
    #[error("settings file {file}: {problem}")]
    Settings { file: String, problem: String },

    /// A tool folder's `tool.toml` (Goal 15, D157).
    #[error("tool file {file}: {problem}")]
    Tool { file: String, problem: String },

    /// A tool folder's `trials.toml` (Goal 23, D222).
    #[error("trials file {file}: {problem}")]
    Trials { file: String, problem: String },

    #[error("layout file {file}: {problem}")]
    Layout { file: String, problem: String },

    #[error("could not read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}
