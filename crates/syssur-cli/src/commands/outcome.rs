use std::error::Error;
use std::fmt;
use std::process::ExitCode;

#[derive(Debug)]
pub(crate) struct CommandOutcome {
    exit_code: ExitCode,
}

impl CommandOutcome {
    pub(crate) const SUCCESS: Self = Self {
        exit_code: ExitCode::SUCCESS,
    };

    pub(crate) fn passed(passed: bool) -> Self {
        Self::from_code(if passed { 0 } else { 1 })
    }

    pub(crate) fn from_code(code: u8) -> Self {
        Self {
            exit_code: ExitCode::from(code),
        }
    }

    pub(crate) fn from_exit_code(exit_code: ExitCode) -> Self {
        Self { exit_code }
    }

    pub(crate) fn exit_code(self) -> ExitCode {
        self.exit_code
    }
}

#[derive(Debug)]
pub(crate) struct CommandError {
    pub(crate) context: Option<String>,
    pub(crate) message: String,
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl CommandError {
    pub(crate) fn new(context: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            context: Some(context.into()),
            message: message.into(),
            source: None,
        }
    }

    pub(crate) fn plain(message: impl Into<String>) -> Self {
        Self::new("Error", message)
    }

    pub(crate) fn message(message: impl Into<String>) -> Self {
        Self {
            context: None,
            message: message.into(),
            source: None,
        }
    }

    pub(crate) fn from_error(
        context: impl Into<String>,
        error: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            context: Some(context.into()),
            message: error.to_string(),
            source: Some(Box::new(error)),
        }
    }
}

impl Error for CommandError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|error| error as &(dyn Error + 'static))
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(context) = &self.context {
            write!(f, "{context}: {}", self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}

pub(crate) type CommandResult = Result<CommandOutcome, CommandError>;

pub(crate) fn print_json(value: &impl serde::Serialize) -> Result<(), CommandError> {
    let output = serde_json::to_string_pretty(value)
        .map_err(|error| CommandError::from_error("JSON output serialization failed", error))?;
    println!("{output}");
    Ok(())
}

pub(crate) fn finish(result: CommandResult) -> ExitCode {
    match result {
        Ok(outcome) => outcome.exit_code(),
        Err(error) => {
            eprintln!("{}", syssur_model::diagnostics::error_chain(&error));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn command_error_preserves_source_chain() {
        let error = CommandError::from_error(
            "open workspace",
            io::Error::new(io::ErrorKind::NotFound, "model.sysml"),
        );

        assert_eq!(
            syssur_model::diagnostics::error_chain(&error),
            "open workspace: model.sysml: model.sysml"
        );
    }
}
