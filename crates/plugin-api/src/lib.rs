//! Metadata passed to statically linked response checks in Request Runner.

/// The host removes parameters from the Content-Type header before dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseMeta<'a> {
    pub status: u16,
    pub media_type: Option<&'a str>,
}

/// Checks can run concurrently. Return a fixed, displayable failure label or
/// `None` on success. Keep checks fast and free of side effects.
pub trait ResponseCheck: Send + Sync {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str>;
}
