//! Convert prepared requests to HTTP and share the selected workspace session.
use std::sync::Arc;

use insomnia_application::{
    contracts::{ExecutionError, ExecutionResponse, PreparedRequest},
    ports::HttpExecutor,
};

use insomnia_domain::{Auth as DomainAuth, Body as DomainBody, SomniaMethod};

use insomnia_request_engine::{
    ApiKeyLocation as EngineApiKeyLocation, Auth as EngineAuth, Body as EngineBody,
    MultipartField as EngineMultipartField, MultipartValue as EngineMultipartValue,
    Request as EngineRequest, RequestEngine,
};

use reqwest::{
    Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
};

#[derive(Clone)]
pub struct HttpExecutorAdapter {
    engine: Arc<RequestEngine>,
    bound_origin: Option<String>,
}

impl HttpExecutorAdapter {
    /// Keep a transport profile bound to its original server after variable resolution.
    pub fn shared(engine: Arc<RequestEngine>, bound_origin: Option<String>) -> Self {
        Self {
            engine,
            bound_origin,
        }
    }

    pub fn new(engine: RequestEngine) -> Self {
        Self::shared(Arc::new(engine), None)
    }
}

impl HttpExecutor for HttpExecutorAdapter {
    async fn execute(&self, request: PreparedRequest) -> Result<ExecutionResponse, ExecutionError> {
        let method = match request.method {
            SomniaMethod::Get => Method::GET,
            SomniaMethod::Post => Method::POST,
            SomniaMethod::Put => Method::PUT,
            SomniaMethod::Patch => Method::PATCH,
            SomniaMethod::Delete => Method::DELETE,
            SomniaMethod::Head => Method::HEAD,
            SomniaMethod::Options => Method::OPTIONS,
            SomniaMethod::WebSocket | SomniaMethod::Sse => {
                return Err(ExecutionError::InvalidRequest(
                    "Use the stream transport".into(),
                ));
            }
        };

        let base_url =
            Url::parse(&request.url).map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;

        if self
            .bound_origin
            .as_deref()
            .is_some_and(|expected| base_url.origin().ascii_serialization() != expected)
        {
            return Err(ExecutionError::InvalidRequest(
                "Server changed. Review OAuth and TLS settings for this request.".into(),
            ));
        }
        let mut headers = HeaderMap::new();

        for header in request.headers {
            let name = HeaderName::from_bytes(header.name.as_bytes())
                .map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;

            let value = HeaderValue::from_str(&header.value)
                .map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;

            headers.append(name, value);
        }

        let query = request
            .query
            .into_iter()
            .map(|param| (param.name, param.value))
            .collect::<Vec<_>>();

        let auth = request.auth.map(|auth| match auth {
            DomainAuth::Basic { username, password } => EngineAuth::Basic { username, password },

            DomainAuth::Bearer { token } => EngineAuth::Bearer { token },

            DomainAuth::ApiKey {
                key,
                value,
                location,
            } => EngineAuth::ApiKey {
                key,
                value,
                location: match location {
                    insomnia_domain::ApiKeyLocation::Header => EngineApiKeyLocation::Header,
                    insomnia_domain::ApiKeyLocation::Query => EngineApiKeyLocation::Query,
                },
            },
        });

        let body = match request.body {
            Some(DomainBody::Raw(value)) => Some(EngineBody::Raw(value)),

            Some(DomainBody::Json(value)) => {
                let json = serde_json::from_str(&value)
                    .map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;

                Some(EngineBody::Json(json))
            }

            Some(DomainBody::Form(fields)) => Some(EngineBody::Form(
                fields
                    .into_iter()
                    .filter(|field| field.enabled)
                    .map(|field| (field.name, field.value))
                    .collect(),
            )),

            Some(DomainBody::Multipart(fields)) => {
                let fields = fields
                    .into_iter()
                    .filter(|field| field.enabled)
                    .map(|field| {
                        let value = match field.value {
                            insomnia_domain::MultipartValue::Text(value) => {
                                EngineMultipartValue::Text(value)
                            }

                            insomnia_domain::MultipartValue::File(path) => {
                                EngineMultipartValue::File(path)
                            }
                        };

                        EngineMultipartField {
                            name: field.name,
                            value,
                        }
                    })
                    .collect();

                Some(EngineBody::Multipart(fields))
            }

            Some(DomainBody::Binary(path)) => {
                let file = tokio::fs::File::open(path)
                    .await
                    .map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;
                let metadata = file
                    .metadata()
                    .await
                    .map_err(|e| ExecutionError::InvalidRequest(e.to_string()))?;
                if !metadata.is_file() {
                    return Err(ExecutionError::InvalidRequest(
                        "Choose a regular file".into(),
                    ));
                }
                // A stream has no size hint. Use the opened file's length for HTTP framing.
                headers.remove(reqwest::header::TRANSFER_ENCODING);
                headers.insert(reqwest::header::CONTENT_LENGTH, metadata.len().into());
                Some(EngineBody::File(file))
            }

            None => None,
        };

        let engine_request = EngineRequest {
            method,
            base_url,
            headers: Some(headers),
            query: Some(query),
            body,
            auth,
            timeout: None,
        };

        let response =
            self.engine.execute(engine_request).await.map_err(|e| {
                match e.downcast_ref::<reqwest::Error>() {
                    Some(err) if err.is_timeout() => ExecutionError::Timeout,
                    Some(err) if err.is_connect() => ExecutionError::Connection,
                    Some(err) if err.is_body() => ExecutionError::BodyRead,
                    Some(_) => ExecutionError::Other("Network error".into()),
                    None => ExecutionError::Other(e.to_string()),
                }
            })?;

        let response_headers = response
            .headers()
            .iter()
            .map(
                |(name, value)| insomnia_application::contracts::ResponseHeader {
                    name: name.to_string(),
                    value: String::from_utf8_lossy(value.as_bytes()).into_owned(),
                },
            )
            .collect();

        Ok(ExecutionResponse {
            status: response.status(),
            headers: response_headers,
            body: response.body().to_vec(),
            elapsed: response.elapsed(),
            body_size: response.body_size(),
            headers_elapsed: response.headers_elapsed,
            full_body: response.full_body,
            dns: response.dns,
            connect: response.connect,
            details: response.details,
        })
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[tokio::test]
    async fn refuses_changed_origin_before_sending() {
        let executor = HttpExecutorAdapter::shared(
            Arc::new(RequestEngine::new()),
            Some("https://api.example.test".into()),
        );
        let request = PreparedRequest {
            method: SomniaMethod::Get,
            url: "https://other.invalid".into(),
            headers: vec![],
            query: vec![],
            auth: None,
            body: None,
        };
        let result = executor.execute(request).await;
        assert!(
            matches!(result,Err(ExecutionError::InvalidRequest(e)) if e.contains("Server changed"))
        );
    }
}
