//! Metadata and ABI for response checks in Request Runner.

/// Stable ABI for a WebAssembly response check. A guest may import only
/// `rustsomnia.media_type_byte(index: i32) -> i32` and must export
/// `rustsomnia_check_v1(status: i32, media_type_length: i32) -> i32`.
pub mod wasm {
    pub const ENTRY: &str = "rustsomnia_check_v1";
    pub const MODULE: &str = "rustsomnia";
    pub const READ_TYPE: &str = "media_type_byte";
    pub const PASS: i32 = 0;
    pub const FAIL: i32 = 1;
}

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
