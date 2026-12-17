mod merge;
mod repo;
pub use sync::Conflict;
mod sync;
#[cfg(test)]
mod tests;

pub use repo::Repo;
pub use sync::{Choice, Config, Mark, Outcome, encode, exchange, fingerprint, generate};
