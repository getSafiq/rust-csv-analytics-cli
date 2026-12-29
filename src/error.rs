use thiserror::Error;

/// Errors returned by the CSV analytics engine.
#[derive(Debug, Error)]
pub enum AnalyticsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("CSV parse error: {0}")]
    Csv(#[from] csv::Error),

    #[error("unknown column '{0}'")]
    UnknownColumn(String),

    #[error("invalid filter expression: {0}")]
    InvalidFilter(String),

    #[error(
        "invalid aggregation specification '{0}': expected func[:column] (e.g. count, sum:amount)"
    )]
    InvalidAggregation(String),

    #[error("JSON serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, AnalyticsError>;
