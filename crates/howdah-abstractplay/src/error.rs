//! Errors from Abstract Play and from reading what it returned.

/// A failure talking to Abstract Play, or reading a game it returned.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Network(String),
    /// The API answered, and the answer is a failure.
    #[error("{0}")]
    Api(String),
    /// A game, challenge or clock could not be read.
    #[error("{0}")]
    Data(String),
}
