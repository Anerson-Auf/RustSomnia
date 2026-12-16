use http::{HeaderName, HeaderValue};
use url::Url;

use insomnia_domain::Body;

use crate::contracts::PreparedRequest;

#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("Unsupported URL scheme: {0}")]
    UnsupportedScheme(String),

    #[error("URL host is missing")]
    MissingHost,

    #[error("Invalid header name at index {index}: {reason}")]
    InvalidHeaderName { index: usize, reason: String },

    #[error("Invalid header value at index {index}: {reason}")]
    InvalidHeaderValue { index: usize, reason: String },

    #[error("Invalid JSON body: {0}")]
    InvalidJsonBody(String),
}

pub struct RequestValidator;

impl RequestValidator {
    pub fn validate(request: &PreparedRequest) -> Result<(), ValidationError> {
        Self::validate_url(&request.url)?;
        Self::validate_headers(&request.headers)?;

        if let Some(Body::Json(body)) = &request.body {
            serde_json::from_str::<serde_json::Value>(body)
                .map_err(|error| ValidationError::InvalidJsonBody(error.to_string()))?;
        }

        Ok(())
    }

    fn validate_url(value: &str) -> Result<(), ValidationError> {
        let url =
            Url::parse(value).map_err(|error| ValidationError::InvalidUrl(error.to_string()))?;

        match url.scheme() {
            "http" | "https" => {}
            scheme => {
                return Err(ValidationError::UnsupportedScheme(scheme.to_string()));
            }
        }

        if url.host_str().is_none() {
            return Err(ValidationError::MissingHost);
        }

        Ok(())
    }

    fn validate_headers(
        headers: &[crate::contracts::PreparedHeader],
    ) -> Result<(), ValidationError> {
        for (index, header) in headers.iter().enumerate() {
            HeaderName::from_bytes(header.name.as_bytes()).map_err(|error| {
                ValidationError::InvalidHeaderName {
                    index,
                    reason: error.to_string(),
                }
            })?;

            HeaderValue::from_bytes(header.value.as_bytes()).map_err(|error| {
                ValidationError::InvalidHeaderValue {
                    index,
                    reason: error.to_string(),
                }
            })?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use insomnia_domain::SomniaMethod;

    use crate::contracts::{PreparedHeader, PreparedRequest};

    fn create_request(
        url: &str,
        headers: Vec<PreparedHeader>,
        body: Option<Body>,
    ) -> PreparedRequest {
        PreparedRequest {
            method: SomniaMethod::Get,
            url: url.into(),
            headers,
            query: Vec::new(),
            body,
            auth: None,
        }
    }

    #[test]
    fn accepts_valid_http_request() {
        let request = create_request(
            "https://api.example.com/users",
            vec![PreparedHeader {
                name: "Content-Type".into(),
                value: "application/json".into(),
            }],
            None,
        );

        assert!(RequestValidator::validate(&request).is_ok());
    }

    #[test]
    fn rejects_invalid_url() {
        let request = create_request("not-a-url", Vec::new(), None);

        assert!(matches!(
            RequestValidator::validate(&request),
            Err(ValidationError::InvalidUrl(_))
        ));
    }

    #[test]
    fn rejects_unsupported_scheme() {
        let request = create_request("ftp://example.com/file", Vec::new(), None);

        assert!(matches!(
            RequestValidator::validate(&request),
            Err(ValidationError::UnsupportedScheme(_))
        ));
    }

    #[test]
    fn rejects_invalid_header_name() {
        let request = create_request(
            "https://example.com",
            vec![PreparedHeader {
                name: "Invalid Header".into(),
                value: "value".into(),
            }],
            None,
        );

        assert!(matches!(
            RequestValidator::validate(&request),
            Err(ValidationError::InvalidHeaderName { .. })
        ));
    }

    #[test]
    fn rejects_invalid_header_value() {
        let request = create_request(
            "https://example.com",
            vec![PreparedHeader {
                name: "X-Test".into(),
                value: "invalid\nvalue".into(),
            }],
            None,
        );

        assert!(matches!(
            RequestValidator::validate(&request),
            Err(ValidationError::InvalidHeaderValue { .. })
        ));
    }

    #[test]
    fn rejects_invalid_json_body() {
        let request = create_request(
            "https://example.com",
            Vec::new(),
            Some(Body::Json("{ invalid json }".into())),
        );

        assert!(matches!(
            RequestValidator::validate(&request),
            Err(ValidationError::InvalidJsonBody(_))
        ));
    }

    #[test]
    fn accepts_valid_json_body() {
        let request = create_request(
            "https://example.com",
            Vec::new(),
            Some(Body::Json(r#"{"name":"test","enabled":true}"#.into())),
        );

        assert!(RequestValidator::validate(&request).is_ok());
    }
}
