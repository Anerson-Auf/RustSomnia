#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Storage is unavailable")]
    Unavailable,

    #[error("Stored data is corrupted: {0}")]
    CorruptedData(String),

    #[error("Storage operation failed: {0}")]
    Other(String),
}
