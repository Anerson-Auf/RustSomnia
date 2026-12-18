/// Returned by the request engine when the next chunk exceeds the response limit.
/// Callers can downcast the error without inspecting the response body or URL.
#[derive(Debug, thiserror::Error)]
#[error("Response exceeds {limit_mib} MiB")]
pub struct ResponseTooLarge {
    pub limit_mib: u64,
    pub bytes_read: u64,
}

impl ResponseTooLarge {
    pub(crate) fn check(bytes_read: u64) -> Result<(), Self> {
        const LIMIT_MIB: u64 = 512;
        if bytes_read > LIMIT_MIB * 1024 * 1024 {
            return Err(Self {
                limit_mib: LIMIT_MIB,
                bytes_read,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_limit_is_inclusive_and_downcastable() {
        let limit = 512 * 1024 * 1024;
        ResponseTooLarge::check(limit).unwrap();
        let error = eyre::Report::from(ResponseTooLarge::check(limit + 1).unwrap_err());
        assert_eq!(error.to_string(), "Response exceeds 512 MiB");
        let typed = error.downcast_ref::<ResponseTooLarge>().unwrap();
        assert_eq!(typed.bytes_read, limit + 1);
        assert_eq!(typed.limit_mib, 512);
    }
}
