use thiserror::Error;

#[derive(Error, Debug)]
pub enum RequestError {
    #[error("request timed out")]
    Timeout,

    #[error("url parse error")]
    UrlParseError(#[from] url::ParseError),

    #[error("connection error")]
    ConnectionError,

    #[error("response body read error")]
    BodyReadError,

    #[error("request body build error")]
    BodyBuildError,

    #[error("invalid header")]
    InvalidHeader,
}
