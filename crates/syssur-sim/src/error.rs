use thiserror::Error;

#[derive(Debug, Error)]
pub enum SimulationError {
    #[error("FMU operation failed: {0}")]
    Fmu(String),
    #[error("Invalid simulation data: {0}")]
    InvalidData(String),
    #[error("Solver network failure: {0}")]
    Network(String),
    #[error("Solver HTTP request failed with status {status}: {message}")]
    HttpStatus { status: u16, message: String },
    #[error("Simulation state synchronization failed: {0}")]
    State(String),
}
