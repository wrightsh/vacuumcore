/// Why a theme could not be loaded or resolved. Every message names the
/// file and, where there is one, the token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("theme {file}{}: {problem}", token.as_ref().map(|t| format!(", token `{t}`")).unwrap_or_default())]
pub struct ThemeError {
    pub file: String,
    pub token: Option<String>,
    pub problem: String,
}

impl ThemeError {
    pub(crate) fn new(file: &str, token: Option<&str>, problem: impl Into<String>) -> Self {
        ThemeError {
            file: file.to_owned(),
            token: token.map(str::to_owned),
            problem: problem.into(),
        }
    }
}
