use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    match syssur_server::run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "syssur-server failed: {}",
                syssur_model::diagnostics::error_chain(&error)
            );
            ExitCode::FAILURE
        }
    }
}
