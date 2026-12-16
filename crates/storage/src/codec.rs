use std::path::PathBuf;

use insomnia_domain::{
    ApiKeyLocation, Auth, Body, FormField, Header, Headers, MultipartField, MultipartValue,
    QueryParam, SomniaMethod,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct StoredHeader {
    name: String,
    value: String,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredQueryParam {
    name: String,
    value: String,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredFormField {
    name: String,
    value: String,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
enum StoredMultipartValue {
    Text(String),
    File(PathBuf),
}

#[derive(Serialize, Deserialize)]
struct StoredMultipartField {
    name: String,
    value: StoredMultipartValue,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
enum StoredBody {
    Raw(String),
    Json(String),
    Form(Vec<StoredFormField>),
    Multipart(Vec<StoredMultipartField>),
    Binary(PathBuf),
}

#[derive(Serialize, Deserialize)]
enum StoredApiKeyLocation {
    Header,
    Query,
}

#[derive(Serialize, Deserialize)]
enum StoredAuth {
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    ApiKey {
        key: String,
        value: String,
        location: StoredApiKeyLocation,
    },
}

pub(crate) fn method_to_str(method: &SomniaMethod) -> &'static str {
    match method {
        SomniaMethod::Get => "GET",
        SomniaMethod::Post => "POST",
        SomniaMethod::Put => "PUT",
        SomniaMethod::Patch => "PATCH",
        SomniaMethod::Delete => "DELETE",
        SomniaMethod::Head => "HEAD",
        SomniaMethod::Options => "OPTIONS",
        SomniaMethod::WebSocket => "WS",
        SomniaMethod::Sse => "SSE",
    }
}

pub(crate) fn str_to_method(raw: &str) -> Result<SomniaMethod, String> {
    match raw {
        "GET" => Ok(SomniaMethod::Get),
        "POST" => Ok(SomniaMethod::Post),
        "PUT" => Ok(SomniaMethod::Put),
        "PATCH" => Ok(SomniaMethod::Patch),
        "DELETE" => Ok(SomniaMethod::Delete),
        "HEAD" => Ok(SomniaMethod::Head),
        "OPTIONS" => Ok(SomniaMethod::Options),
        "WS" => Ok(SomniaMethod::WebSocket),
        "SSE" => Ok(SomniaMethod::Sse),
        other => Err(format!("Unknown HTTP method: {other}")),
    }
}

pub(crate) fn serialize_headers(headers: &Headers) -> Result<String, serde_json::Error> {
    let dto: Vec<StoredHeader> = headers
        .entries
        .iter()
        .map(|h| StoredHeader {
            name: h.name.clone(),
            value: h.value.clone(),
            enabled: h.enabled,
        })
        .collect();
    serde_json::to_string(&dto)
}

pub(crate) fn deserialize_headers(raw: &str) -> Result<Headers, serde_json::Error> {
    let dto: Vec<StoredHeader> = serde_json::from_str(raw)?;
    Ok(Headers {
        entries: dto
            .into_iter()
            .map(|h| Header {
                name: h.name,
                value: h.value,
                enabled: h.enabled,
            })
            .collect(),
    })
}

pub(crate) fn serialize_query(query: &[QueryParam]) -> Result<String, serde_json::Error> {
    let dto: Vec<StoredQueryParam> = query
        .iter()
        .map(|q| StoredQueryParam {
            name: q.name.clone(),
            value: q.value.clone(),
            enabled: q.enabled,
        })
        .collect();
    serde_json::to_string(&dto)
}

pub(crate) fn deserialize_query(raw: &str) -> Result<Vec<QueryParam>, serde_json::Error> {
    let dto: Vec<StoredQueryParam> = serde_json::from_str(raw)?;
    Ok(dto
        .into_iter()
        .map(|q| QueryParam {
            name: q.name,
            value: q.value,
            enabled: q.enabled,
        })
        .collect())
}

pub(crate) fn serialize_body(body: Option<&Body>) -> Result<Option<String>, serde_json::Error> {
    let Some(body) = body else {
        return Ok(None);
    };

    let dto = match body {
        Body::Raw(s) => StoredBody::Raw(s.clone()),
        Body::Json(s) => StoredBody::Json(s.clone()),
        Body::Form(fields) => StoredBody::Form(
            fields
                .iter()
                .map(|f| StoredFormField {
                    name: f.name.clone(),
                    value: f.value.clone(),
                    enabled: f.enabled,
                })
                .collect(),
        ),
        Body::Multipart(fields) => StoredBody::Multipart(
            fields
                .iter()
                .map(|f| StoredMultipartField {
                    name: f.name.clone(),
                    value: match &f.value {
                        MultipartValue::Text(t) => StoredMultipartValue::Text(t.clone()),
                        MultipartValue::File(p) => StoredMultipartValue::File(p.clone()),
                    },
                    enabled: f.enabled,
                })
                .collect(),
        ),
        Body::Binary(path) => StoredBody::Binary(path.clone()),
    };

    serde_json::to_string(&dto).map(Some)
}

pub(crate) fn deserialize_body(raw: Option<&str>) -> Result<Option<Body>, serde_json::Error> {
    let Some(raw) = raw else {
        return Ok(None);
    };

    let dto: StoredBody = serde_json::from_str(raw)?;
    Ok(Some(match dto {
        StoredBody::Raw(s) => Body::Raw(s),
        StoredBody::Json(s) => Body::Json(s),
        StoredBody::Form(fields) => Body::Form(
            fields
                .into_iter()
                .map(|f| FormField {
                    name: f.name,
                    value: f.value,
                    enabled: f.enabled,
                })
                .collect(),
        ),
        StoredBody::Multipart(fields) => Body::Multipart(
            fields
                .into_iter()
                .map(|f| MultipartField {
                    name: f.name,
                    value: match f.value {
                        StoredMultipartValue::Text(t) => MultipartValue::Text(t),
                        StoredMultipartValue::File(p) => MultipartValue::File(p),
                    },
                    enabled: f.enabled,
                })
                .collect(),
        ),
        StoredBody::Binary(path) => Body::Binary(path),
    }))
}

pub(crate) fn serialize_auth(auth: Option<&Auth>) -> Result<Option<String>, serde_json::Error> {
    let Some(auth) = auth else {
        return Ok(None);
    };

    let dto = match auth {
        Auth::Basic { username, password } => StoredAuth::Basic {
            username: username.clone(),
            password: password.clone(),
        },
        Auth::Bearer { token } => StoredAuth::Bearer {
            token: token.clone(),
        },
        Auth::ApiKey {
            key,
            value,
            location,
        } => StoredAuth::ApiKey {
            key: key.clone(),
            value: value.clone(),
            location: match location {
                ApiKeyLocation::Header => StoredApiKeyLocation::Header,
                ApiKeyLocation::Query => StoredApiKeyLocation::Query,
            },
        },
    };

    serde_json::to_string(&dto).map(Some)
}

pub(crate) fn deserialize_auth(raw: Option<&str>) -> Result<Option<Auth>, serde_json::Error> {
    let Some(raw) = raw else {
        return Ok(None);
    };

    let dto: StoredAuth = serde_json::from_str(raw)?;
    Ok(Some(match dto {
        StoredAuth::Basic { username, password } => Auth::Basic { username, password },
        StoredAuth::Bearer { token } => Auth::Bearer { token },
        StoredAuth::ApiKey {
            key,
            value,
            location,
        } => Auth::ApiKey {
            key,
            value,
            location: match location {
                StoredApiKeyLocation::Header => ApiKeyLocation::Header,
                StoredApiKeyLocation::Query => ApiKeyLocation::Query,
            },
        },
    }))
}
