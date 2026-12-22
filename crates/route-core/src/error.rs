use thiserror::Error;

/// Unified error type across the Rust core engine.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("RTZ XML parse error: {0}")]
    XmlParse(String),

    #[error("Invalid route structure: {0}")]
    InvalidRoute(String),

    #[error("Invalid coordinate for waypoint '{waypoint_id}': lat={lat}, lon={lon}")]
    InvalidCoordinate {
        waypoint_id: String,
        lat: f64,
        lon: f64,
    },

    #[error("Invalid subdivision parameter: {0}")]
    InvalidSubdivisionConfig(String),

    #[error("Export error: {0}")]
    Export(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type CoreResult<T> = Result<T, CoreError>;
