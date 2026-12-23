use std::error::Error;

/// Formats an error and each of its distinct causes from outermost to innermost.
pub fn error_chain(error: &(dyn Error + 'static)) -> String {
    let mut messages = Vec::new();
    let mut current = Some(error);
    while let Some(error) = current {
        let message = error.to_string();
        if !message.is_empty()
            && messages
                .last()
                .is_none_or(|previous: &String| previous != &message)
        {
            messages.push(message);
        }
        current = error.source();
    }
    messages.join(": ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[derive(Debug)]
    struct TestError {
        message: &'static str,
        source: Option<Box<dyn Error + 'static>>,
    }

    impl fmt::Display for TestError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(self.message)
        }
    }

    impl Error for TestError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.source.as_deref()
        }
    }

    #[test]
    fn error_chain_preserves_all_distinct_causes() {
        let error = TestError {
            message: "open workspace",
            source: Some(Box::new(TestError {
                message: "read project",
                source: Some(Box::new(TestError {
                    message: "file missing",
                    source: None,
                })),
            })),
        };

        assert_eq!(
            error_chain(&error),
            "open workspace: read project: file missing"
        );
    }

    #[test]
    fn error_chain_deduplicates_repeated_wrapper_messages() {
        let error = TestError {
            message: "save failed",
            source: Some(Box::new(TestError {
                message: "save failed",
                source: None,
            })),
        };

        assert_eq!(error_chain(&error), "save failed");
    }
}
